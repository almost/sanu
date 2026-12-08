//! Diffs of HTML and Django templates: what the marks cover, where the rows come
//! from, how the old side takes the new side's breaks, and what happens when the
//! layout refuses a side.

use sanu::diff::{Diff, OldBreaks, Options, Pair, TextSide, WIDEST, diff};
use sanu::language::html::refusing;
use sanu::language::{Language, Problem};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::{Cell, Row};
use sanu::source::Kind;

const HTML: Option<Language> = Some(Language::Html);

const WIDTHS: [u16; 4] = [40, 62, 128, WIDEST];

fn cell(row: &Row, side: TextSide) -> Option<&Cell> {
    match side {
        TextSide::Old => row.old.as_ref(),
        TextSide::New => row.new.as_ref(),
    }
}

/// The text of each marked token of one side that is not a space, leaving out
/// the rows that come from `skip_line`.
fn marked_on(found: &Diff, side: TextSide, skip_line: Option<usize>) -> Vec<String> {
    let mut marked = vec![];
    for cell in found.rows.iter().filter_map(|row| cell(row, side)) {
        let lines = cell.lines;
        if skip_line.is_some_and(|line| lines.is_some_and(|it| it.first == line)) {
            continue;
        }
        let tokens = cell.tokens.iter();
        let tokens = tokens.filter(|it| it.mark != Mark::Unchanged && it.kind != Kind::Space);
        marked.extend(tokens.map(|token| cell.text[token.range.clone()].to_string()));
    }
    marked
}

fn marked(found: &Diff) -> (Vec<String>, Vec<String>) {
    let old = marked_on(found, TextSide::Old, None);
    (old, marked_on(found, TextSide::New, None))
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|it| it.to_string()).collect()
}

/// Each row of one side as its original lines and text. Checks that each token's
/// place in the original holds its text.
#[track_caller]
fn places(found: &Diff, original: &str, side: TextSide) -> Vec<String> {
    let lines: Vec<&str> = original.lines().collect();
    let mut shown = vec![];
    for cell in found.rows.iter().filter_map(|row| cell(row, side)) {
        let numbers = cell.lines.unwrap();
        shown.push(format!("{}-{} {}", numbers.first, numbers.last, cell.text));
        for token in &cell.tokens {
            let place = token.origin.unwrap();
            let line = lines[place.line - 1];
            let units: Vec<u16> = line.encode_utf16().skip(place.column).collect();
            let there = String::from_utf16(&units).unwrap();
            let text = &cell.text[token.range.clone()];
            assert!(there.starts_with(text), "{text:?} is not at {place:?}");
        }
    }
    shown
}

/// The rows of one side, as the text they show.
fn shown(found: &Diff, side: TextSide) -> String {
    let cells = found.rows.iter().filter_map(|row| cell(row, side));
    let lines: Vec<&str> = cells.map(|cell| cell.text.as_str()).collect();
    lines.join("\n") + "\n"
}

/// Whether a token has a mark, or a line is a change.
fn any_change(found: &Diff) -> bool {
    let rows = found.rows.iter();
    let mut cells = rows.flat_map(|row| [&row.old, &row.new]).flatten();
    cells.any(|cell| {
        let mut tokens = cell.tokens.iter();
        cell.changed || tokens.any(|token| token.mark != Mark::Unchanged)
    })
}

const OLD_LINK: &str = "<div>
  <a class=\"button\" href=\"{{ order.url }}\" title=\"Save\">Go</a>
</div>
";

const NEW_LINK: &str = "<div>
  <a class=\"button\" href=\"{{ order.url }}\" title=\"Save it all now\">Go</a>
</div>
";

#[test]
fn a_short_change_that_pushes_a_tag_over_the_width() {
    // The old tag fits in 62 columns and the new one does not.
    let found = diff(OLD_LINK, NEW_LINK, HTML, 62);
    assert_eq!(found.as_written, None);
    assert!(!found.formatting_only && !found.used_safety_net);
    assert_eq!(found.matched_by, Some(MatchedBy::Words));
    assert_eq!(found.old_breaks, OldBreaks::Copied);
    assert_eq!(
        places(&found, OLD_LINK, TextSide::Old),
        [
            "1-1 <div>",
            "2-2   <a class=\"button\"",
            "2-2      href=\"{{ order.url }}\"",
            "2-2      title=\"Save\">Go</a>",
            "3-3 </div>",
        ]
    );
    assert_eq!(
        places(&found, NEW_LINK, TextSide::New),
        [
            "1-1 <div>",
            "2-2   <a class=\"button\"",
            "2-2      href=\"{{ order.url }}\"",
            "2-2      title=\"Save it all now\">Go</a>",
            "3-3 </div>",
        ]
    );
    // Each row has both sides, so the rows pair up.
    let rows = found.rows.iter();
    assert!(
        rows.clone()
            .all(|row| row.old.is_some() && row.new.is_some())
    );
    assert_eq!(marked(&found), (vec![], strings(&["it", "all", "now"])));

    // The other way round, the old side joins as the new side does.
    let found = diff(NEW_LINK, OLD_LINK, HTML, 62);
    assert_eq!(found.old_breaks, OldBreaks::Copied);
    assert_eq!(
        places(&found, NEW_LINK, TextSide::Old)[1],
        "2-2   <a class=\"button\" href=\"{{ order.url }}\" title=\"Save it all now\">Go</a>"
    );
    assert_eq!(found.rows.len(), 3);

    // Where both sides wrap, or neither, the old side keeps its own breaks.
    for width in [40, 128, WIDEST] {
        let found = diff(OLD_LINK, NEW_LINK, HTML, width);
        assert_eq!(found.old_breaks, OldBreaks::Own, "at {width}");
        assert_eq!(marked(&found).1, ["it", "all", "now"], "at {width}");
    }
}

#[test]
fn an_added_attribute_copies_the_breaks_round_the_rest() {
    let old = "<p>\n  <a class=\"button\" href=\"{{ order.url }}\">Go</a>\n</p>\n";
    let new =
        "<p>\n  <a class=\"button\" href=\"{{ order.url }}\" title=\"Save it\">Go</a>\n</p>\n";
    let found = diff(old, new, HTML, 50);
    assert_eq!(found.old_breaks, OldBreaks::Copied);
    assert_eq!(
        shown(&found, TextSide::Old),
        "<p>\n  <a class=\"button\"\n     href=\"{{ order.url }}\">Go</a>\n</p>\n"
    );
    assert_eq!(marked(&found).1, ["title", "=", "\"", "Save", "it", "\""]);

    // A tag at another column on the old side keeps its attributes under its first.
    let old = "<p>\n    <a class=\"button\" href=\"{{ order.url }}\">Go</a>\n</p>\n";
    let found = diff(old, new, HTML, 50);
    assert_eq!(found.old_breaks, OldBreaks::Copied);
    assert_eq!(
        shown(&found, TextSide::Old),
        "<p>\n    <a class=\"button\"\n       href=\"{{ order.url }}\">Go</a>\n</p>\n"
    );
}

#[test]
fn only_safe_separators_is_formatting() {
    let old = "<div>
  <a  class=\"b\"
     href=\"{% url 'x' a %}\"   title=\"{{ t|upper }}\">x</a>
</div>
";
    let new = "<div>
  <a class=\"b\" href=\"{% url 'x' a %}\"
 title=\"{{ t|upper }}\">x</a>
</div>
";
    for width in [20, 40, 62, 128, WIDEST] {
        let found = diff(old, new, HTML, width);
        assert_eq!(found.as_written, None);
        assert!(found.formatting_only, "at {width}");
        assert_eq!(found.matched_by, None);
        assert!(!any_change(&found), "at {width}");
        places(&found, old, TextSide::Old);
        places(&found, new, TextSide::New);
    }
}

/// The marks of a diff at each width, and with one side or the other refused,
/// leaving out the line that makes it refuse. Refused, both sides show as written
/// with their own lines and places. No template makes the layout refuse by itself,
/// so a test hook refuses the side that holds a marker.
#[track_caller]
fn assert_marks_everywhere(old: &str, new: &str, expected: (&[&str], &[&str])) {
    let expected = (strings(expected.0), strings(expected.1));
    for width in WIDTHS {
        let found = diff(old, new, HTML, width);
        assert_eq!(found.as_written, None);
        assert!(!found.used_safety_net);
        assert_eq!(marked(&found), expected, "at {width}");
        places(&found, old, TextSide::Old);
        places(&found, new, TextSide::New);
    }
    let plain = "<input checked>\n";
    let refuse = "<input {# refuse #}checked>\n";
    for (refused, old_first, new_first) in [
        (TextSide::Old, refuse, plain),
        (TextSide::New, plain, refuse),
    ] {
        let (old, new) = (format!("{old_first}{old}"), format!("{new_first}{new}"));
        for width in WIDTHS {
            let found = refusing("{# refuse #}", || diff(&old, &new, HTML, width));
            let why = found.as_written.as_ref().unwrap();
            assert_eq!(why.side, refused);
            let reason = (why.reason.problem, why.reason.detail.as_str());
            assert_eq!(reason, (Problem::Formatter, "refused for a test"));
            assert_eq!(found.old_breaks, OldBreaks::Own);
            assert_eq!(shown(&found, TextSide::Old), old);
            assert_eq!(shown(&found, TextSide::New), new);
            for (side, text) in [(TextSide::Old, &old), (TextSide::New, &new)] {
                let rows = places(&found, text, side);
                for (index, row) in rows.iter().enumerate() {
                    let number = index + 1;
                    assert!(row.starts_with(&format!("{number}-{number} ")), "{row}");
                }
            }
            let marks = (
                marked_on(&found, TextSide::Old, Some(1)),
                marked_on(&found, TextSide::New, Some(1)),
            );
            assert_eq!(marks, expected, "{refused:?} refused at {width}");
        }
    }
}

const LABEL: &str = "<p>{{ order.label|title }}</p>
<a class=\"button\" href=\"{{ order.url }}\" title=\"{{ order.label|title }}\">Go</a>
";

#[test]
fn a_filter_edit_marks_only_the_filter() {
    let new = LABEL.replace("|title", "|upper");
    assert_marks_everywhere(LABEL, &new, (&["title", "title"], &["upper", "upper"]));
}

#[test]
fn a_dotted_part_edit_marks_only_that_part() {
    let new = LABEL.replace("order.label", "order.name");
    assert_marks_everywhere(LABEL, &new, (&["label", "label"], &["name", "name"]));
    // A part in the middle.
    let old = "<p>{{ a.b.c }}</p>\n<a title=\"{{ a.b.c }}\">x</a>\n";
    let new = old.replace("a.b.c", "a.d.c");
    assert_marks_everywhere(old, &new, (&["b", "b"], &["d", "d"]));
}

#[test]
fn a_directive_argument_edit_keeps_the_rest_matched() {
    let old = "<p>{% url 'orders:detail' order.pk x %}</p>
<a class=\"button\" href=\"{% url 'orders:detail' order.pk x %}\">Go</a>
";
    let new = old.replace(" x %}", " y %}");
    assert_marks_everywhere(old, &new, (&["x", "x"], &["y", "y"]));
    // A word in a quoted argument, inside the attribute's own quotes.
    let new = old.replace("'orders:detail'", "'orders:edit'");
    assert_marks_everywhere(old, &new, (&["detail", "detail"], &["edit", "edit"]));
}

/// A tag and text diff with both sides formatted, at every width.
#[track_caller]
fn assert_tag_and_text_diff(old: &str, new: &str, expected: (&[&str], &[&str])) {
    let expected = (strings(expected.0), strings(expected.1));
    for width in WIDTHS {
        let found = diff(old, new, HTML, width);
        assert_eq!(found.as_written, None);
        assert_eq!(found.matched_by, Some(MatchedBy::Words));
        assert!(!found.used_safety_net);
        assert_eq!(marked(&found), expected, "at {width}");
        places(&found, old, TextSide::Old);
        places(&found, new, TextSide::New);
    }
}

#[test]
fn templates_that_do_not_parse_still_diff() {
    // An omitted closing tag.
    let old = "<ul>\n  <li class=\"first\">One\n  <li>Two\n</ul>\n";
    let new = "<ul>\n  <li class=\"first\">One\n  <li>Three\n</ul>\n";
    assert_tag_and_text_diff(old, new, (&["Two"], &["Three"]));
    let new = "<ul>\n  <li class=\"first\">One\n  <li id=\"b\">Two\n</ul>\n";
    assert_tag_and_text_diff(old, new, (&[], &["id", "=", "\"", "b", "\""]));
    // A form opened inside `{% if %}`.
    let old = "{% if edit %}<form method=\"post\" action=\"{% url 'save' %}\">{% else %}<form method=\"get\">{% endif %}
  {{ form.name }}
</form>
";
    let new = old.replace("form.name", "form.email");
    assert_tag_and_text_diff(old, &new, (&["name"], &["email"]));
    let new = old.replace("method=\"get\"", "method=\"get\" class=\"plain\"");
    assert_tag_and_text_diff(old, &new, (&[], &["class", "=", "\"", "plain", "\""]));
}

#[test]
fn conditional_attributes_stay_as_written_and_the_rest_wraps() {
    let old = "<form method=\"POST\" {% if multi %}enctype=\"multipart/form-data\"{% endif %}>
  <input type=\"text\" name=\"query\" class=\"wide\">{{ form|bootstrap }}
</form>
";
    let new = old.replace("form|bootstrap", "form|crispy");
    let found = diff(old, &new, HTML, 40);
    assert_eq!(found.as_written, None);
    assert_eq!(
        marked(&found),
        (strings(&["bootstrap"]), strings(&["crispy"]))
    );
    assert_eq!(
        places(&found, old, TextSide::Old),
        [
            "1-1 <form method=\"POST\" {% if multi %}enctype=\"multipart/form-data\"{% endif %}>",
            "2-2   <input type=\"text\"",
            "2-2          name=\"query\"",
            "2-2          class=\"wide\">{{ form|bootstrap }}",
            "3-3 </form>",
        ]
    );
    for width in WIDTHS {
        let found = diff(old, &new, HTML, width);
        assert_eq!(found.as_written, None);
        assert!(!found.used_safety_net);
        assert_eq!(marked(&found).1, ["crispy"], "at {width}");
    }
    // A change inside the tag itself.
    let new = old.replace("{% if multi %}", "{% if many %}");
    let found = diff(old, &new, HTML, 40);
    assert_eq!(marked(&found), (strings(&["multi"]), strings(&["many"])));
}

/// The rows that show a change with nothing marked on them.
fn changed_but_unmarked(found: &Diff) -> Vec<String> {
    let cells = found
        .rows
        .iter()
        .flat_map(|row| [&row.old, &row.new])
        .flatten();
    let cells = cells.filter(|cell| {
        cell.changed
            && cell
                .tokens
                .iter()
                .all(|token| token.mark == Mark::Unchanged)
    });
    cells.map(|cell| cell.text.clone()).collect()
}

#[test]
fn a_conditional_attribute_that_goes_marks_only_itself() {
    let old = "<div>
  <button
    type=\"button\"
    class=\"btn dropdown-toggle\"
    {% if locked %}disabled{% endif %}
    aria-haspopup=\"true\">Pick</button>
</div>
";
    let new = old.replace("    {% if locked %}disabled{% endif %}\n", "");
    for width in WIDTHS {
        for (old, new) in [(old, new.as_str()), (new.as_str(), old)] {
            let found = diff(old, new, HTML, width);
            assert_eq!(found.as_written, None);
            assert!(!found.used_safety_net);
            assert_eq!(
                changed_but_unmarked(&found),
                Vec::<String>::new(),
                "at {width}"
            );
            let all = [marked(&found).0, marked(&found).1].concat();
            assert_eq!(
                all,
                ["{%", "if", "locked", "%}", "disabled", "{%", "endif", "%}"]
            );
        }
    }
}

#[test]
fn an_edit_only_to_spaces_in_an_unsafe_gap() {
    // A space between two `{{ }}` that splits one attribute into two. The tokens
    // are the same, and the gap is no token, so only the safety net shows it.
    let old = "<p>x</p>\n<a href=\"/\" {{ a }}{{ b }}>y</a>\n";
    let new = "<p>x</p>\n<a href=\"/\" {{ a }} {{ b }}>y</a>\n";
    for width in WIDTHS {
        let found = diff(old, new, HTML, width);
        assert_eq!(found.as_written, None);
        assert!(found.used_safety_net, "at {width}");
        assert!(any_change(&found));
    }
    // With another change in the file, the safety net does not run, and the gap's
    // edit shows nothing.
    let new = new.replace("x", "z");
    let found = diff(old, &new, HTML, 40);
    assert!(!found.used_safety_net);
    assert_eq!(marked(&found), (strings(&["x"]), strings(&["z"])));
}

#[test]
fn a_pair_refuses_once_for_every_width() {
    let old = "<p>{{ order.label|title }}</p>\n<input {# refuse #}checked>\n";
    let new = old.replace("|title", "|upper");
    refusing("{# refuse #}", || {
        let pair = Pair::new(old, &new, HTML, Options::default());
        for width in [WIDEST, 40, 62] {
            let found = pair.at(width);
            let why = found.as_written.as_ref().unwrap();
            assert_eq!((why.side, why.reason.from_line), (TextSide::Old, Some(2)));
            assert_eq!(found.matched_by, Some(MatchedBy::Words));
            assert_eq!(marked(&found), (strings(&["title"]), strings(&["upper"])));
            assert_eq!(found.rows.len(), 2);
        }
    });
}

/// Both sides formatted, and the change shows at every width.
#[track_caller]
fn assert_visible(old: &str, new: &str) -> Diff {
    for width in WIDTHS {
        let found = diff(old, new, HTML, width);
        assert_eq!(found.as_written, None);
        assert!(!found.formatting_only, "{old:?} against {new:?}");
        assert!(!found.used_safety_net, "{old:?} against {new:?}");
        assert!(any_change(&found), "{old:?} against {new:?}");
    }
    diff(old, new, HTML, 40)
}

/// The marked tokens of each side, spaces and all.
fn all_marked(found: &Diff) -> (Vec<String>, Vec<String>) {
    let side = |side| {
        let cells = found.rows.iter().filter_map(|row| cell(row, side));
        let tokens = cells.flat_map(|cell| {
            let marked = cell.tokens.iter().filter(|it| it.mark != Mark::Unchanged);
            marked.map(|token| cell.text[token.range.clone()].to_string())
        });
        tokens.collect::<Vec<_>>()
    };
    (side(TextSide::Old), side(TextSide::New))
}

#[test]
fn small_changes_show() {
    // A space between inline tags, added and taken away.
    let found = assert_visible("<p><b>x</b><i>y</i></p>\n", "<p><b>x</b> <i>y</i></p>\n");
    assert_eq!(all_marked(&found), (vec![], strings(&[" "])));
    let found = assert_visible("<p><b>x</b> <i>y</i></p>\n", "<p><b>x</b><i>y</i></p>\n");
    assert_eq!(all_marked(&found), (strings(&[" "]), vec![]));
    // A blank line in text, added and taken away.
    let found = assert_visible("<p>\none\ntwo\n</p>\n", "<p>\none\n\ntwo\n</p>\n");
    let rows = found.rows.iter();
    let changed = rows.filter(|row| row.new.as_ref().is_some_and(|cell| cell.changed));
    assert_eq!(changed.count(), 1);
    assert_visible("<p>\none\n\ntwo\n</p>\n", "<p>\none\ntwo\n</p>\n");
    // A CSS edit in a style block.
    let found = assert_visible(
        "<style>\np { color: red; margin: 0 }\n</style>\n",
        "<style>\np { color: blue; margin: 0 }\n</style>\n",
    );
    assert_eq!(marked(&found), (strings(&["red"]), strings(&["blue"])));
    // Two declarations swap, in a style block and in a style attribute.
    assert_visible(
        "<style>\np { color: red; margin: 0 }\n</style>\n",
        "<style>\np { margin: 0; color: red }\n</style>\n",
    );
    assert_visible(
        "<p style=\"color: red; margin: 0\">x</p>\n",
        "<p style=\"margin: 0; color: red\">x</p>\n",
    );
}

#[test]
fn reflow_keeps_everything_else() {
    let old = "<pre class=\"code\"   id=\"listing\">  a\n\n    b  </pre>
<textarea  name=\"t\"\n  rows=\"3\">  x\n  y</textarea>
<script  type=\"module\">let a  =  \"<b  c=d>\";\n</script>
<style  media=\"print\">p {  color:  red;\n  margin: 0 }</style>
<!--  <a  b=c>  -->{#  <a  b=c>  #}{% comment %}<a  b=c>{% endcomment %}
{% verbatim %}<a  b=c\n  d=e>{% endverbatim %}
<p  title=\"two  spaces &amp;  more\"   class=\"lead\"
   data-x='{{ a|default:\"b  c\" }}'>&nbsp;one  two\n\n  three &#x26; four</p>
<a class=\"button\" href=\"{{ order.url }}\" title=\"Save\">Go</a>
";
    let new = old.replace("title=\"Save\"", "title=\"Save it all now, please\"");
    let kept = [
        "  a\n\n    b  </pre>",
        ">  x\n  y</textarea>",
        ">let a  =  \"<b  c=d>\";\n</script>",
        ">p {  color:  red;\n  margin: 0 }</style>",
        "<!--  <a  b=c>  -->{#  <a  b=c>  #}{% comment %}<a  b=c>{% endcomment %}",
        "{% verbatim %}<a  b=c\n  d=e>{% endverbatim %}",
        "title=\"two  spaces &amp;  more\"",
        "data-x='{{ a|default:\"b  c\" }}'>&nbsp;one  two\n\n  three &#x26; four</p>",
    ];
    for width in WIDTHS {
        let found = diff(old, &new, HTML, width);
        assert_eq!(found.as_written, None);
        for side in [TextSide::Old, TextSide::New] {
            let text = shown(&found, side);
            for kept in kept {
                assert!(text.contains(kept), "{kept:?} at {width} in {text}");
            }
        }
        let added = marked(&found).1;
        assert_eq!(added, ["it", "all", "now", ",", "please"], "at {width}");
        places(&found, old, TextSide::Old);
        places(&found, &new, TextSide::New);
    }
}
