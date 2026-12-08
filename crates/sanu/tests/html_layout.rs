//! The restricted layout of HTML and Django templates, which changes only the safe
//! separators of start tags, and the check that refuses any other change.

use sanu::diff::{Diff, OldBreaks, TextSide, WIDEST, diff};
use sanu::language::html::{UNDER_FIRST, refusing, safe_separators};
use sanu::language::{Language, Plugin, Problem};
use sanu::layout::lay_out;
use sanu::marks::Mark;
use sanu::source::{Kind, Source};
use sanu::walk::walk_same_code;

const HTML: Option<Language> = Some(Language::Html);

fn html() -> &'static dyn Plugin {
    Language::Html.plugin().unwrap()
}

/// Lays out at a width, checks that only safe separators changed, and that the
/// layout at the widest and back gives the same text.
#[track_caller]
fn format(text: &str, width: u16) -> String {
    let formatted = html().format(text, width).unwrap();
    assert_eq!(without_separators(text), without_separators(&formatted));
    let (from, to) = (html().read(text), html().read(&formatted));
    html().same_meaning(&from, &to).unwrap();
    let wide = html().format(&formatted, WIDEST).unwrap();
    assert_eq!(wide, html().format(text, WIDEST).unwrap());
    assert_eq!(html().format(&wide, width).unwrap(), formatted);
    assert_eq!(html().format(&formatted, width).unwrap(), formatted);
    formatted
}

/// Every byte that is not in a safe separator.
fn without_separators(text: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for range in safe_separators(text) {
        out += &text[at..range.start];
        at = range.end;
    }
    out + &text[at..]
}

const LINK: &str = "<div>
  <a class=\"button primary\"   href=\"{{ order.url }}\"
        title=\"{{ order.label|title }}\" data-id=\"12\">Go</a>
</div>
";

#[test]
fn wraps_at_40_and_joins_at_128() {
    assert_eq!(
        format(LINK, 40),
        "<div>
  <a class=\"button primary\"
     href=\"{{ order.url }}\"
     title=\"{{ order.label|title }}\"
     data-id=\"12\">Go</a>
</div>
"
    );
    assert_eq!(
        format(LINK, 128),
        "<div>
  <a class=\"button primary\" href=\"{{ order.url }}\" title=\"{{ order.label|title }}\" data-id=\"12\">Go</a>
</div>
"
    );
    assert_eq!(format(LINK, WIDEST), format(LINK, 128));
}

#[test]
fn a_deep_tag_goes_in_by_four() {
    let text = "                        <span class=\"one two\" id=\"three\">x</span>\n";
    assert_eq!(
        format(text, 40),
        "                        <span
                            class=\"one two\"
                            id=\"three\">x</span>
"
    );
    // Text before a tag counts towards its column, but not towards its indent.
    let text = "<p>Some words and then a link <a href=\"/a\" title=\"b\">c</a></p>\n";
    assert_eq!(
        format(text, 40),
        "<p>Some words and then a link <a
    href=\"/a\"
    title=\"b\">c</a></p>
"
    );
}

#[test]
fn a_tag_that_fits_goes_on_one_line() {
    let text = "<input\n  type=\"text\"\n  name=\"q\">\n";
    assert_eq!(format(text, 40), "<input type=\"text\" name=\"q\">\n");
    // Each tag on a line starts where the one before it ended.
    let text = "<b class=\"aaaaaaaaaa\">x</b><i class=\"bbbbbbbbbb\" id=\"c\">y</i>\n";
    assert_eq!(
        format(text, 40),
        "<b class=\"aaaaaaaaaa\">x</b><i
    class=\"bbbbbbbbbb\"
    id=\"c\">y</i>
"
    );
}

#[test]
fn a_tag_with_conditional_attributes_stays_as_written() {
    let text = "<p>
<form   method=\"POST\"  {% if multi %}enctype=\"x\"{% endif %}  action=\"/save/the/booking/now\">
  <input   type=\"text\"   name=\"q\"   class=\"wide field\"   placeholder=\"Search\">
</form>
";
    assert_eq!(
        format(text, 40),
        "<p>
<form   method=\"POST\"  {% if multi %}enctype=\"x\"{% endif %}  action=\"/save/the/booking/now\">
  <input type=\"text\"
         name=\"q\"
         class=\"wide field\"
         placeholder=\"Search\">
</form>
"
    );
    let layout = lay_out(text, Language::Html, 40);
    assert_eq!(layout.as_written, None);
    // A change to a gap of that tag is not formatting.
    let (a, b) = (
        html().read(text),
        html().read(&text.replacen("   method", " method", 1)),
    );
    let refusal = html().same_meaning(&a, &b).unwrap_err();
    assert_eq!(
        (refusal.problem, refusal.from_line),
        (Problem::Code, Some(2))
    );
}

#[test]
fn a_test_can_make_the_layout_refuse() {
    let text = "<p>\n<a  href=\"x\">{# refuse #}</a>\n";
    let refusal = refusing("{# refuse #}", || html().format(text, 40)).unwrap_err();
    assert_eq!(refusal.problem, Problem::Formatter);
    assert_eq!(refusal.from_line, Some(2));
    let layout = refusing("{# refuse #}", || lay_out(text, Language::Html, 40));
    assert_eq!(layout.as_written, Some(refusal.clone()));
    assert_eq!(layout.source.text, text);
    let new = text.replace("x", "y");
    let found = refusing("{# refuse #}", || diff(text, &new, HTML, 40));
    let as_written = found.as_written.unwrap();
    assert_eq!(
        (as_written.side, as_written.reason),
        (TextSide::Old, refusal)
    );
    assert!(html().format(text, 40).is_ok());
}

/// How much deeper than its source line the deepest row of the layout is, in
/// columns, with a tab to the next multiple of 8.
fn deepest_past_its_source(text: &str, width: u16) -> usize {
    let formatted = format(text, width);
    let indent = |line: &str| {
        let space = line.chars().take_while(|c| *c == ' ' || *c == '\t');
        space.fold(0usize, |column, c| match c {
            '\t' => (column / 8 + 1) * 8,
            _ => column + 1,
        })
    };
    let mut source = text.lines();
    let mut base = 0;
    let mut deepest = 0;
    for line in formatted.lines() {
        // A row that starts with `<` or text starts a source line, as the layout
        // only adds breaks before attributes.
        let trimmed = line.trim_start();
        let is_attribute = !trimmed.starts_with('<') && !trimmed.is_empty();
        if !is_attribute {
            base = indent(source.next().unwrap());
        }
        deepest = deepest.max(indent(line).saturating_sub(base));
    }
    deepest
}

#[test]
fn many_long_tags_on_one_line_do_not_creep_right() {
    let cell = "<td class=\"cell number right\" data-sort=\"12\" title=\"Twelve of them\">12</td>";
    let row = format!(
        "    <tr class=\"row odd\" id=\"row-1\" data-kind=\"booking\">{}</tr>",
        cell.repeat(6)
    );
    let text = format!("<table>\n{row}\n{row}\n</table>\n");
    for width in [40, 128] {
        let deepest = deepest_past_its_source(&text, width);
        assert!(deepest <= UNDER_FIRST, "{deepest} at {width}");
    }
    let formatted = format(&text, 40);
    let lines: Vec<&str> = formatted.lines().collect();
    assert_eq!(
        lines[1..8],
        [
            "    <tr class=\"row odd\"",
            "        id=\"row-1\"",
            "        data-kind=\"booking\"><td",
            "        class=\"cell number right\"",
            "        data-sort=\"12\"",
            "        title=\"Twelve of them\">12</td><td",
            "        class=\"cell number right\"",
        ]
    );
    // Tabs count to the next multiple of 8.
    let text = format!("\t\t{}\n", cell.repeat(3));
    for width in [40, 128] {
        assert!(deepest_past_its_source(&text, width) <= UNDER_FIRST);
    }
}

#[test]
fn a_django_construct_keeps_the_breaks_it_touches() {
    let text = "<a  href=\"x\"\n   {{ attrs }}  id=\"z\">t</a>\n";
    assert_eq!(format(text, 40), text);
    assert_eq!(format(text, WIDEST), text);
    let text = "<a  href=\"x\"\n   title={{ t }}\n   id=\"z\">t</a>\n";
    assert_eq!(format(text, WIDEST), text);
}

#[test]
fn protected_regions_stay_as_they_are() {
    let text = "<pre class=\"code\"   id=\"listing\">  a\n\n    b  </pre>
<textarea  name=\"t\"\n  rows=\"3\">  x\n  y</textarea>
<script  type=\"module\">let a  =  \"<b  c=d>\";\n</script>
<style  media=\"print\">p {  color:  red;\n  margin: 0 }</style>
<!--  <a  b=c>  -->{#  <a  b=c>  #}{% comment %}<a  b=c>{% endcomment %}
{% verbatim %}<a  b=c\n  d=e>{% endverbatim %}
<p  title=\"two  spaces &amp;  more\"
   data-x='{{ a|default:\"b  c\" }}'>&nbsp;one  two\n\n  three &#x26; four</p>
";
    for width in [20, 40, 128, WIDEST] {
        let formatted = format(text, width);
        for kept in [
            "  a\n\n    b  </pre>",
            ">  x\n  y</textarea>",
            ">let a  =  \"<b  c=d>\";\n</script>",
            ">p {  color:  red;\n  margin: 0 }</style>",
            "<!--  <a  b=c>  -->{#  <a  b=c>  #}{% comment %}<a  b=c>{% endcomment %}",
            "{% verbatim %}<a  b=c\n  d=e>{% endverbatim %}",
            "title=\"two  spaces &amp;  more\"",
            "data-x='{{ a|default:\"b  c\" }}'>&nbsp;one  two\n\n  three &#x26; four</p>",
        ] {
            assert!(
                formatted.contains(kept),
                "{kept:?} at {width} in {formatted}"
            );
        }
    }
    assert_eq!(
        format(text, WIDEST).lines().take(2).collect::<Vec<_>>(),
        ["<pre class=\"code\" id=\"listing\">  a", ""]
    );
}

/// Whether both sides are formatted and the change shows.
#[track_caller]
fn assert_a_change(old: &str, new: &str) {
    for width in [40, WIDEST] {
        let found = diff(old, new, HTML, width);
        assert_eq!(found.as_written, None);
        assert!(!found.formatting_only, "{old:?} against {new:?}");
        assert!(!found.used_safety_net, "{old:?} against {new:?}");
        assert!(marked(&found), "{old:?} against {new:?}");
    }
}

/// Whether a token has a mark, or a line is a change. A blank line that came or
/// went has no token to mark.
fn marked(found: &Diff) -> bool {
    let mut cells = found
        .rows
        .iter()
        .flat_map(|row| [&row.old, &row.new])
        .flatten();
    cells.any(|cell| {
        let mut tokens = cell.tokens.iter();
        cell.changed || tokens.any(|token| token.mark != Mark::Unchanged)
    })
}

#[test]
fn changes_that_are_not_formatting() {
    // Two CSS declarations swap, in a style block and in a style attribute.
    assert_a_change(
        "<style>\np { color: red; margin: 0 }\n</style>\n",
        "<style>\np { margin: 0; color: red }\n</style>\n",
    );
    assert_a_change(
        "<p style=\"color: red; margin: 0\">x</p>\n",
        "<p style=\"margin: 0; color: red\">x</p>\n",
    );
    // A space between inline tags, added and taken away.
    assert_a_change("<p><b>x</b><i>y</i></p>\n", "<p><b>x</b> <i>y</i></p>\n");
    assert_a_change("<p><b>x</b> <i>y</i></p>\n", "<p><b>x</b><i>y</i></p>\n");
    // A blank line in text.
    assert_a_change("<p>\none\ntwo\n</p>\n", "<p>\none\n\ntwo\n</p>\n");
    // Spaces in a value, and the spelling of its quotes.
    assert_a_change("<a title=\"a b\">x</a>\n", "<a title=\"a  b\">x</a>\n");
    assert_a_change("<a title=\"a\">x</a>\n", "<a title='a'>x</a>\n");
}

#[test]
fn only_safe_separators_is_formatting() {
    let old = "<div>\n  <a  class=\"b\"\n     href=\"{{ u }}\">x</a>\n</div>\n";
    let new = "<div>\n  <a class=\"b\" href=\"{{ u }}\">x</a>\n</div>\n";
    for width in [20, 40, WIDEST] {
        let found = diff(old, new, HTML, width);
        assert_eq!(found.as_written, None);
        assert!(found.formatting_only);
        assert!(!marked(&found));
    }
}

#[test]
fn same_meaning_refuses_a_gap_outside_a_separator() {
    let check = |a: &Source, b: &Source| html().same_meaning(a, b);
    let read = |text: &str| html().read(text);
    // A space before the `>` is a token.
    let refusal = check(&read("<a b=c>\n<p>"), &read("<a b=c >\n<p>")).unwrap_err();
    assert_eq!(refusal.problem, Problem::Code);
    assert_eq!((refusal.from_line, refusal.to_line), (Some(1), Some(1)));
    // A comment that moved past a tag, which the walk lets through.
    let (a, b) = (
        read("<i></i><!--c--><b></b>"),
        read("<i></i><b></b><!--c-->"),
    );
    assert!(walk_same_code(html(), &a, &b).is_ok());
    assert_eq!(check(&a, &b).unwrap_err().problem, Problem::Comment);
    // A gap that holds no token and is not a safe separator. The walk does not look
    // at gaps.
    let words = |text: &str| {
        let tokens = vec![(0..1, Kind::Text), (text.len() - 1..text.len(), Kind::Text)];
        Source::new(text.to_string(), tokens)
    };
    let (a, b) = (words("a\nb"), words("a  b"));
    assert!(walk_same_code(html(), &a, &b).is_ok());
    let refusal = check(&a, &b).unwrap_err();
    assert_eq!(refusal.problem, Problem::Code);
    assert_eq!((refusal.from_line, refusal.to_line), (Some(2), Some(1)));
    // A Django string whose quotes changed.
    let refusal = check(&read("{{ f|d:'x' }}"), &read("{{ f|d:\"x\" }}")).unwrap_err();
    assert_eq!(refusal.problem, Problem::String);
    // A safe separator on one side only.
    assert!(check(&read("<a b=c  d=e>"), &read("<a b=c\nd=e>")).is_ok());
    assert!(check(&read("<a b=c  d=e>"), &read("<a b=c  d=e  >")).is_err());
}

/// Each row of one side as its original lines and text, and each token's place in
/// the original as its text there.
#[track_caller]
fn assert_places(found: &Diff, original: &str, side: TextSide) -> Vec<String> {
    let lines: Vec<&str> = original.lines().collect();
    let mut shown = vec![];
    for row in &found.rows {
        let cell = match side {
            TextSide::Old => &row.old,
            TextSide::New => &row.new,
        };
        let Some(cell) = cell else { continue };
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

#[test]
fn wrapped_rows_keep_their_original_places() {
    let old = "<p>é <a class=\"b\" href=\"/x\" title=\"s\">Go</a></p>\n";
    let new = "<p>é <a class=\"b\" href=\"/x\" title=\"a longer title\">Go</a></p>\n";
    let found = diff(old, new, HTML, 40);
    assert_eq!(found.as_written, None);
    assert!(!found.formatting_only);
    // The old side takes the new side's breaks.
    assert_eq!(found.old_breaks, OldBreaks::Copied);
    assert_eq!(
        assert_places(&found, old, TextSide::Old),
        [
            "1-1 <p>é <a class=\"b\"",
            "1-1         href=\"/x\"",
            "1-1         title=\"s\">Go</a></p>",
        ]
    );
    assert_eq!(
        assert_places(&found, new, TextSide::New),
        [
            "1-1 <p>é <a class=\"b\"",
            "1-1         href=\"/x\"",
            "1-1         title=\"a longer title\">Go</a></p>",
        ]
    );
    let changed = found.rows.iter().filter_map(|row| row.new.as_ref());
    let changed = changed.flat_map(|cell| {
        let marked = cell.tokens.iter().filter(|token| token.mark == Mark::Added);
        marked.map(|token| cell.text[token.range.clone()].to_string())
    });
    assert_eq!(
        changed.collect::<Vec<_>>(),
        ["a", " ", "longer", " ", "title"]
    );

    // A tag over three lines, put on one, keeps the lines it came from.
    let old = "<a\n  href=\"/x\"\n  id=\"y\">a</a>\n<p>b</p>\n";
    let new = "<a\n  href=\"/x\"\n  id=\"y\">a</a>\n<p>c</p>\n";
    let found = diff(old, new, HTML, 40);
    assert_eq!(
        assert_places(&found, old, TextSide::Old),
        ["1-3 <a href=\"/x\" id=\"y\">a</a>", "4-4 <p>b</p>"]
    );
}
